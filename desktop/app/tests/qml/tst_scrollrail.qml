// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// ScrollRail shows while its view moves and for a moment after the last move,
// however long the motion lasts, and can sit on the view itself when the view
// is a row of a Column, where the wheel still glides it.
Item {
    id: root
    width: 640
    height: 480

    Flickable {
        id: flick
        width: 300
        height: 200
        contentWidth: 300
        contentHeight: 2000
        clip: true
    }

    ScrollRail {
        id: rail
        flick: flick
    }

    Column {
        id: column
        x: 320
        width: 300
        spacing: 8

        Rectangle {
            id: above
            width: parent.width
            height: 40
            color: "#ccc"
        }

        ListView {
            id: list
            width: parent.width
            height: 200
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            model: 50
            delegate: Rectangle {
                required property int index
                width: list.width
                height: 40
                color: index % 2 ? "#ddd" : "#eee"
            }
            ScrollRail { id: listRail; flick: list; parent: list }
        }

        Rectangle {
            id: below
            width: parent.width
            height: 40
            color: "#ccc"
        }
    }

    TestCase {
        name: "ScrollRail"
        when: windowShown

        property bool savedReduceMotion: false

        function initTestCase() {
            savedReduceMotion = Appearance.reduceMotion
        }

        function init() {
            Appearance.reduceMotion = false
            flick.contentY = 0
            list.contentY = 0
            tryVerify(() => !rail.shown && !listRail.shown, 3000, "both rails at rest")
        }

        function cleanup() {
            Appearance.reduceMotion = savedReduceMotion
        }

        function test_shows_while_moving_and_for_a_moment_after() {
            flick.contentY = 10
            verify(rail.shown, "shows as soon as the view moves")
            // A long motion keeps it shown past the first hold.
            for (let i = 0; i < 8; i++) {
                wait(150)
                flick.contentY += 10
            }
            const lastMove = Date.now()
            verify(rail.shown, "still shown while moving")
            tryVerify(() => !rail.shown, 3000, "hides once the view rests")
            verify(Date.now() - lastMove >= 800, "held for a moment after the last move: " + (Date.now() - lastMove) + " ms")
        }

        function test_rail_on_its_view_stays_out_of_the_column() {
            verify(listRail.parent === list)
            verify(listRail.onView)
            compare(below.y, above.height + column.spacing + list.height + column.spacing,
                "the column places just its three rows")
            compare(listRail.y, 0)
            compare(listRail.x, list.width - listRail.width - listRail.inset)
            compare(listRail.height, list.height)
            verify(listRail.visible)
            // It doesn't scroll away with the rows.
            list.contentY = 400
            compare(listRail.y, 0)
        }

        function test_wheel_glides_a_view_with_its_rail_inside() {
            Appearance.reduceMotion = true
            mouseWheel(list, list.width / 2, list.height / 2, 0, -120)
            verify(list.contentY > 0, "the rail's wheel scrolled the list")
            verify(listRail.shown)
        }
    }
}
