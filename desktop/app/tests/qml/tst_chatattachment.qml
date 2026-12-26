// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// A file in the chat sits on the side of whoever sent it, shows its name and
// size, opens on a click (or shows its folder when it can't open), and offers
// Open, Show in folder and Remove from chat. A picture shows large and opens
// in the chat's viewer; a video shows a play button and opens in its app. One
// that still has to go says how far it is and can be cancelled, several files
// one by one.
Item {
    id: root
    width: 600
    height: 300

    ChatAttachment {
        id: attachment
        width: root.width
        title: "report.pdf"
        size: "2 KB"
        mine: true
        canOpen: true
        canShowInFolder: true
        timestamp: 1700000000
    }

    SignalSpy { id: viewSpy; target: attachment; signalName: "viewRequested" }
    SignalSpy { id: openSpy; target: attachment; signalName: "openRequested" }
    SignalSpy { id: folderSpy; target: attachment; signalName: "showInFolderRequested" }
    SignalSpy { id: removeSpy; target: attachment; signalName: "removeRequested" }
    SignalSpy { id: menuSpy; target: attachment; signalName: "menuRequested" }
    SignalSpy { id: cancelSpy; target: attachment; signalName: "cancelRequested" }
    SignalSpy { id: cancelFileSpy; target: attachment; signalName: "cancelFileRequested" }
    SignalSpy { id: retrySpy; target: attachment; signalName: "retryRequested" }
    SignalSpy { id: resumeSpy; target: attachment; signalName: "resumeRequested" }

    TestCase {
        name: "ChatAttachment"
        when: windowShown

        function init() {
            attachment.mine = true
            attachment.kind = "file"
            attachment.title = "report.pdf"
            attachment.size = "2 KB"
            attachment.thumbUrl = ""
            attachment.media = ""
            attachment.mediaUrl = ""
            attachment.canOpen = true
            attachment.canShowInFolder = true
            attachment.dayLabel = ""
            attachment.queueState = ""
            attachment.progress = 0
            attachment.reason = ""
            attachment.files = "[]"
            attachment.fileCount = 0
            attachment.filesShown = attachment.fewFiles
            tryCompare(findChild(attachment, "fileList"), "height", 0, 1000)
            // Neither hovered nor focused, as an earlier test may have left it.
            mouseMove(root, 1, root.height - 1)
            root.forceActiveFocus()
            viewSpy.clear()
            openSpy.clear()
            folderSpy.clear()
            removeSpy.clear()
            menuSpy.clear()
            cancelSpy.clear()
            cancelFileSpy.clear()
            retrySpy.clear()
            resumeSpy.clear()
        }

        function test_a_file_that_waits_has_cancel_beside_it_and_changes_nothing_else_once_sent() {
            const plain = attachment.height
            attachment.queueState = "waiting"
            attachment.fileCount = 1
            tryCompare(findChild(attachment, "actions"), "opacity", 1, 1000)
            verify(findChild(attachment, "size").text !== "2 KB", "it says that it waits")
            verify(findChild(attachment, "cancelButton").visible)
            verify(!findChild(attachment, "removeButton").visible && !findChild(attachment, "openButton").visible)
            compare(attachment.height, plain)
            findChild(attachment, "cancelButton").clicked()
            compare(cancelSpy.count, 1)
            attachment.queueState = ""
            compare(attachment.height, plain, "no jump when it's sent")
            verify(findChild(attachment, "removeButton").visible)
        }

        function test_one_on_its_way_shows_how_far_it_is() {
            const track = findChild(attachment, "progressTrack")
            tryCompare(track, "opacity", 0, 1000)
            attachment.queueState = "sending"
            attachment.progress = 0.5
            tryCompare(track, "opacity", 1, 1000)
            tryVerify(() => Math.abs(findChild(attachment, "progressFill").width - track.width / 2) < 1, 1000)
            verify(!findChild(attachment, "resumeButton").visible)
            attachment.queueState = "paused"
            findChild(attachment, "resumeButton").clicked()
            compare(resumeSpy.count, 1)
        }

        function test_one_that_didnt_go_says_why_and_offers_to_try_again() {
            attachment.queueState = "failed"
            attachment.reason = "Not enough space on the other device"
            compare(findChild(attachment, "size").text, attachment.reason)
            verify(findChild(attachment, "cancelButton").visible, "to remove it")
            findChild(attachment, "retryButton").clicked()
            compare(retrySpy.count, 1)
        }

        function test_several_files_are_cancelled_one_by_one() {
            const names = []
            for (let i = 0; i < 40; i++)
                names.push("photo " + i + ".jpg")
            attachment.queueState = "waiting"
            attachment.files = JSON.stringify(names)
            attachment.fileCount = 500
            verify(findChild(attachment, "cancelFile2") !== null)
            verify(findChild(attachment, "cancelFile3") === null, "a few at first, however many there are")
            findChild(attachment, "cancelFile1").clicked()
            compare(cancelFileSpy.count, 1)
            compare(cancelFileSpy.signalArguments[0][0], 1)
            compare(cancelFileSpy.signalArguments[0][1], "photo 1.jpg")

            findChild(attachment, "moreFiles").clicked()
            tryVerify(() => findChild(attachment, "cancelFile22") !== null)
            verify(findChild(attachment, "cancelFile23") === null)
            verify(!findChild(attachment, "unlistedFiles").visible)
            findChild(attachment, "moreFiles").clicked()
            verify(!findChild(attachment, "moreFiles").visible)
            verify(findChild(attachment, "unlistedFiles").visible, "the rest are counted")

            // On their way they go together.
            attachment.queueState = "sending"
            attachment.files = "[]"
            tryCompare(findChild(attachment, "fileList"), "height", 0, 1000)
        }

        function test_sent_files_are_on_the_right_and_received_ones_on_the_left() {
            const bubble = findChild(attachment, "bubble")
            verify(bubble.x > attachment.width - bubble.width - 40, "against the right edge")
            attachment.mine = false
            tryVerify(() => bubble.x < 40, 1000, "against the left edge")
        }

        function test_it_shows_its_name_and_size() {
            compare(findChild(attachment, "name").text, "report.pdf")
            compare(findChild(attachment, "size").text, "2 KB")
        }

        function test_without_an_image_it_shows_a_file_icon() {
            verify(findChild(attachment, "fileIcon").visible)
            verify(!findChild(attachment, "thumb").visible)
        }

        function test_an_image_on_this_pc_shows_as_a_thumbnail() {
            attachment.kind = "photo"
            attachment.thumbUrl = "data:image/png;base64,"
                + "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
            tryVerify(() => findChild(attachment, "thumb").visible, 2000)
            verify(!findChild(attachment, "fileIcon").visible)
        }

        function test_a_click_opens_it_or_shows_its_folder() {
            const bubble = findChild(attachment, "bubble")
            mouseClick(bubble)
            compare(openSpy.count, 1)
            compare(folderSpy.count, 0)
            attachment.canOpen = false
            mouseClick(bubble)
            compare(openSpy.count, 1)
            compare(folderSpy.count, 1)
        }

        function test_a_file_not_on_this_pc_says_so_and_offers_only_remove() {
            attachment.canOpen = false
            attachment.canShowInFolder = false
            verify(findChild(attachment, "size").text.indexOf("2 KB") === 0)
            verify(findChild(attachment, "size").text.length > "2 KB".length)
            verify(!findChild(attachment, "openButton").visible)
            verify(!findChild(attachment, "folderButton").visible)
            verify(findChild(attachment, "removeButton").visible)
            mouseClick(findChild(attachment, "bubble"))
            compare(openSpy.count + folderSpy.count, 0)
        }

        function test_its_buttons_ask_for_what_they_say() {
            findChild(attachment, "openButton").clicked()
            findChild(attachment, "folderButton").clicked()
            findChild(attachment, "removeButton").clicked()
            compare(openSpy.count, 1)
            compare(folderSpy.count, 1)
            compare(removeSpy.count, 1)
        }

        function test_the_buttons_show_when_it_has_focus() {
            const actions = findChild(attachment, "actions")
            tryCompare(actions, "opacity", 0, 1000)
            findChild(attachment, "bubble").forceActiveFocus()
            tryCompare(actions, "opacity", 1, 1000)
        }

        function test_enter_opens_it() {
            const bubble = findChild(attachment, "bubble")
            bubble.forceActiveFocus()
            keyClick(Qt.Key_Return)
            compare(openSpy.count, 1)
        }

        readonly property string pngUrl: "data:image/png;base64,"
            + "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="

        function test_a_picture_shows_large_and_opens_in_the_viewer() {
            const plain = findChild(attachment, "bubble").height
            attachment.title = "IMG_1.png"
            attachment.media = "image"
            attachment.mediaUrl = pngUrl
            attachment.thumbUrl = pngUrl
            tryVerify(() => findChild(attachment, "picture").visible, 2000)
            verify(!findChild(attachment, "fileIcon").visible)
            verify(findChild(attachment, "bubble").height > plain * 2, "larger than a file's row")
            compare(findChild(attachment, "name").text, "IMG_1.png")
            mouseClick(findChild(attachment, "bubble"))
            compare(viewSpy.count, 1)
            compare(openSpy.count, 0, "not in another app")
            findChild(attachment, "bubble").forceActiveFocus()
            keyClick(Qt.Key_Return)
            compare(viewSpy.count, 2)
            findChild(attachment, "openButton").clicked()
            compare(openSpy.count, 1, "Open still opens it in its app")
        }

        function test_a_picture_that_cant_be_drawn_opens_as_a_file() {
            attachment.media = "image"
            attachment.mediaUrl = "file:///nowhere/missing.png"
            tryVerify(() => findChild(attachment, "fileIcon").visible, 10000)
            mouseClick(findChild(attachment, "bubble"))
            compare(viewSpy.count, 0)
            compare(openSpy.count, 1)
        }

        function test_a_video_shows_a_play_button_and_opens_in_its_app() {
            attachment.title = "trip.mp4"
            attachment.media = "video"
            verify(findChild(attachment, "videoTile").visible)
            verify(findChild(attachment, "playBadge").visible)
            verify(!findChild(attachment, "fileIcon").visible)
            mouseClick(findChild(attachment, "bubble"))
            compare(openSpy.count, 1)
            compare(viewSpy.count, 0)
        }

        function test_other_files_open_in_their_app() {
            attachment.title = "report.pdf"
            mouseClick(findChild(attachment, "bubble"))
            compare(openSpy.count, 1)
            compare(viewSpy.count, 0)
            verify(!findChild(attachment, "videoTile").visible)
            verify(!findChild(attachment, "picture").visible)
        }

        function test_a_day_label_adds_room_above_it() {
            const plain = attachment.height
            attachment.dayLabel = "Today"
            verify(attachment.height > plain)
        }

        function test_right_click_asks_for_the_context_menu() {
            const bubble = findChild(attachment, "bubble")
            mouseClick(bubble, bubble.width / 2, bubble.height / 2, Qt.RightButton)
            compare(menuSpy.count, 1)
            compare(openSpy.count, 0, "right-click opens the menu, not the file")
        }
    }
}
