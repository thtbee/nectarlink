// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// How the Messages page lays out a conversation: newest at the bottom (a
// list view that runs from the bottom up, with the newest message first), so a
// short one sits at the bottom, and the reader's place stays when a message
// arrives or a bubble changes height. The page itself is in tst_messageslist.qml.
Item {
    id: root
    width: 300
    height: 200

    SyncModel { id: model }

    // Newest first: "m<n>" for n from `newest` down to `oldest`.
    function rows(newest, oldest) {
        const out = []
        for (let i = newest; i >= oldest; i--)
            out.push({ id: "m" + i, tall: 0 })
        return out
    }

    ListView {
        id: view
        anchors.fill: parent
        clip: true
        verticalLayoutDirection: ListView.BottomToTop
        spacing: 6
        boundsBehavior: Flickable.StopAtBounds
        model: model
        delegate: Rectangle {
            id: item
            required property string json
            required property string rid
            readonly property var row: JSON.parse(json)
            width: view.width
            height: 40 + row.tall
            color: "#ccc"
        }
    }

    function bottomOf(index) {
        const item = view.itemAtIndex(index)
        return item ? view.contentItem.mapToItem(root, 0, item.y + item.height).y : NaN
    }
    function topOf(index) {
        const item = view.itemAtIndex(index)
        return item ? view.contentItem.mapToItem(root, 0, item.y).y : NaN
    }

    TestCase {
        name: "ChatList"
        when: windowShown

        function init() {
            model.clear()
            model.sync(root.rows(59, 20))
            view.positionViewAtBeginning()
            wait(30)
        }

        function test_a_short_conversation_sits_at_the_bottom() {
            model.clear()
            model.sync(root.rows(1, 0))
            view.positionViewAtBeginning()
            wait(30)
            fuzzyCompare(root.bottomOf(0), root.height, 1)
            verify(root.topOf(1) > 40, "the older one above the newer")
        }

        function test_a_new_message_keeps_the_reader_in_place_when_scrolled_up() {
            view.contentY -= 300
            wait(30)
            const before = root.topOf(model.indexOfId("m50"))
            model.sync(root.rows(60, 20))
            wait(30)
            fuzzyCompare(root.topOf(model.indexOfId("m50")), before, 1)
        }

        function test_a_bubble_growing_at_the_newest_end_stays_at_the_bottom() {
            const next = root.rows(59, 20)
            next[0].tall = 100
            model.sync(next)
            wait(30)
            fuzzyCompare(root.bottomOf(0), root.height, 1)
        }
    }
}
