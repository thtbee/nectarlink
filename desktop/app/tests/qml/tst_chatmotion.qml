// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// How the Chat page moves (docs/technical/motion.md): a note comes in below
// and the others make room, also when the page scrolls to stay at the end;
// older notes, another chat and scrolling move nothing by themselves.
Item {
    id: root
    width: 100
    height: 100

    ListModel { id: plain }
    Window {
        id: win
        property bool placing: false
        width: 900
        height: 620
        ChatPage {
            id: page
            anchors.fill: parent
            deviceId: "phone-1"
            deviceName: "Pixel 9"
        }
    }

    function note(id) {
        return { entryId: String(id), kind: "note", noteId: "n" + id, text: "Note " + id, incoming: id % 3 === 0,
                 timestamp: 1700000000 + id * 60, prevTimestamp: 1700000000 + id * 60 - 60, title: "", size: "", thumbUrl: "",
                 itemCount: 1, canOpen: false, canShowInFolder: false, media: "", mediaUrl: "", noteState: "", queueId: "",
                 queueState: "", progress: 0, reason: "", files: "[]", fileCount: 0 }
    }

    TestCase {
        name: "ChatMotion"
        when: windowShown

        readonly property ListView list: findChild(page, "chatNoteList")
        readonly property ListGlides glides: findChild(page, "noteGlides")

        function initTestCase() {
            win.show()
            verify(waitForRendering(win.contentItem, 3000))
        }
        function cleanup() { Appearance.reduceMotion = true }
        // A chat with this many notes, read and still.
        function open(count) {
            Appearance.reduceMotion = false
            ChatModel.reset()
            ChatModel.loading = true
            for (let i = 100; i < 100 + count; i++)
                ChatModel.addRow(root.note(i))
            ChatModel.loading = false
            list.followLatest = true
            settle()
        }
        function settle() {
            // Made first: a row only glides once it has been there a moment.
            list.forceLayout()
            wait(130)
            tryVerify(still, 2000, "nothing moves any more")
        }
        function rows() {
            const out = []
            for (let i = 0; i < list.count; i++) {
                const item = list.itemAtIndex(i)
                if (item)
                    out.push(item)
            }
            return out
        }
        function still() {
            return !glides.fresh && glides.offset === 0
                && rows().every(r => !r.glide.moving && !r.layer.enabled && r.opacity === 1)
        }
        function drawnY(item) { return item.mapToItem(win.contentItem, 0, 0).y }

        function test_a_note_comes_in_below_and_the_others_make_room_data() {
            return [{ tag: "a long chat", count: 40 }, { tag: "a short one", count: 3 }]
        }
        function test_a_note_comes_in_below_and_the_others_make_room(data) {
            open(data.count)
            const last = list.itemAtIndex(data.count - 1), was = drawnY(last)
            ChatModel.addRow(root.note(500))
            tryVerify(() => last.glide.moving, 1000)
            const made = list.itemAtIndex(data.count)
            verify(made && made.glide.moving && made.opacity < 1, "it comes")
            verify(drawnY(last) > was - 25 && drawnY(last) <= was + 1, "from where it was: " + (drawnY(last) - was))
            tryVerify(still, 2000)
            fuzzyCompare(drawnY(last), was - made.height - list.spacing, 0.01)
        }

        function test_a_deleted_note_goes_and_the_others_close_the_gap() {
            // The stand-in for ChatModel fills itself anew for this.
            open(0)
            for (let i = 0; i < 40; i++)
                plain.append(root.note(i))
            list.model = plain
            glides.refill()
            settle()
            const above = list.itemAtIndex(35), was = drawnY(above), by = list.itemAtIndex(37).height + list.spacing
            plain.remove(37)
            tryVerify(() => above.glide.moving, 1000)
            verify(drawnY(above) < was + 25, "from where it was: " + (drawnY(above) - was))
            tryVerify(still, 2000)
            fuzzyCompare(drawnY(above), was + by, 0.01)
            list.model = ChatModel
        }

        function test_reading_back_and_older_notes_move_nothing() {
            open(60)
            list.followLatest = false
            for (let i = 0; i < 12; i++) {
                list.contentY -= 50
                list.forceLayout()
                verify(rows().every(r => !r.glide.moving), "scrolled " + i)
                wait(12)
            }
            const probe = list.itemAtIndex(list.indexAt(100, list.contentY + 200)), was = drawnY(probe)
            for (let i = 0; i < 20; i++)
                ChatModel.insert(i, root.note(50 + i))
            for (let i = 0; i < 8; i++) {
                list.forceLayout()
                verify(rows().every(r => !r.glide.moving && r.opacity === 1), "older ones, frame " + i)
                fuzzyCompare(drawnY(probe), was, 0.01)
                wait(16)
            }
            // One that comes in below doesn't move what's being read.
            wait(130)
            ChatModel.append(root.note(700))
            list.forceLayout()
            wait(40)
            fuzzyCompare(drawnY(probe), was, 0.01)
            settle()
        }

        function test_what_opens_above_the_box_takes_the_notes_along() {
            open(40)
            const last = list.itemAtIndex(39), was = drawnY(last)
            ChatModel.online = false
            tryVerify(() => glides.offset !== 0, 1000)
            verify(drawnY(last) > was - 15, "from where it was: " + (drawnY(last) - was))
            tryVerify(still, 2000)
            verify(drawnY(last) < was - 15)
            ChatModel.online = true
            settle()
            fuzzyCompare(drawnY(last), was, 0.01)
        }

        function test_with_reduced_motion_nothing_travels() {
            open(40)
            Appearance.reduceMotion = true
            const last = list.itemAtIndex(39), was = drawnY(last)
            ChatModel.addRow(root.note(500))
            tryVerify(() => drawnY(last) < was, 1000)
            compare(glides.offset, 0)
            verify(!last.glide.moving)
            settle()
        }
    }
}
