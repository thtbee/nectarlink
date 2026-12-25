// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The chat's picture viewer shows one picture at a time, goes through the
// others with the arrows, asks for Copy, Open in app and Save as by entry
// id, and closes on Esc.
Item {
    id: root
    width: 900
    height: 600

    readonly property string png: "data:image/png;base64,"
        + "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="

    function picture(id, title, canCopy) {
        return { entryId: id, title: title, url: png, size: "2 KB", timestamp: 1700000000,
                 incoming: true, canCopy: canCopy }
    }

    PictureViewer {
        id: viewer
        anchors.fill: parent
        deviceName: "Pixel"
    }

    SignalSpy { id: copySpy; target: viewer; signalName: "copyRequested" }
    SignalSpy { id: openSpy; target: viewer; signalName: "openRequested" }
    SignalSpy { id: saveSpy; target: viewer; signalName: "saveAsRequested" }
    SignalSpy { id: closedSpy; target: viewer; signalName: "closed" }

    TestCase {
        name: "PictureViewer"
        when: windowShown

        function init() {
            viewer.index = -1
            viewer.pictures = [root.picture("1", "one.jpg", true), root.picture("2", "two.gif", false),
                               root.picture("3", "three.png", true)]
            copySpy.clear()
            openSpy.clear()
            saveSpy.clear()
            closedSpy.clear()
        }

        function test_it_shows_nothing_until_opened() {
            verify(!viewer.opened)
            tryCompare(viewer, "visible", false, 1000)
            viewer.openAt(1)
            verify(viewer.opened)
            tryCompare(viewer, "visible", true, 1000)
            compare(findChild(viewer, "title").text, "two.gif")
            verify(findChild(viewer, "caption").text.indexOf("Pixel") >= 0, "says who sent it")
        }

        function test_the_arrows_go_through_the_pictures() {
            viewer.openAt(0)
            verify(!findChild(viewer, "previousButton").visible, "nothing before the first")
            keyClick(Qt.Key_Right)
            compare(viewer.index, 1)
            keyClick(Qt.Key_Right)
            compare(viewer.index, 2)
            keyClick(Qt.Key_Right)
            compare(viewer.index, 2, "stays on the last")
            verify(!findChild(viewer, "nextButton").visible)
            findChild(viewer, "previousButton").clicked()
            compare(viewer.index, 1)
        }

        function test_escape_closes_it() {
            viewer.openAt(2)
            keyClick(Qt.Key_Escape)
            verify(!viewer.opened)
            compare(closedSpy.count, 1)
        }

        function test_its_buttons_ask_for_the_picture_shown() {
            viewer.openAt(2)
            findChild(viewer, "copyButton").clicked()
            findChild(viewer, "openButton").clicked()
            findChild(viewer, "saveAsButton").clicked()
            compare(copySpy.signalArguments[0][0], "3")
            compare(openSpy.signalArguments[0][0], "3")
            compare(saveSpy.signalArguments[0][0], "3")
            compare(saveSpy.signalArguments[0][1], root.png)
        }

        function test_copy_is_only_for_pictures_that_can_be_copied() {
            viewer.openAt(1)
            verify(!findChild(viewer, "copyButton").visible)
            keyClick(Qt.Key_C, Qt.ControlModifier)
            compare(copySpy.count, 0)
            viewer.step(1)
            verify(findChild(viewer, "copyButton").visible)
            keyClick(Qt.Key_C, Qt.ControlModifier)
            compare(copySpy.count, 1)
        }

        function test_a_new_list_keeps_the_picture_shown() {
            viewer.openAt(1)
            viewer.replacePictures([root.picture("0", "zero.jpg", true), root.picture("1", "one.jpg", true),
                                    root.picture("2", "two.gif", false)])
            compare(viewer.index, 2)
            compare(findChild(viewer, "title").text, "two.gif")
            viewer.replacePictures([root.picture("0", "zero.jpg", true)])
            verify(!viewer.opened, "it closes when its picture is gone")
            compare(closedSpy.count, 1)
        }

        function test_plus_and_minus_zoom() {
            viewer.openAt(0)
            const stage = findChild(viewer, "stage")
            keyClick(Qt.Key_Plus)
            verify(stage.zoom > 1)
            keyClick(Qt.Key_Minus)
            keyClick(Qt.Key_Minus)
            compare(stage.zoom, 1, "never smaller than fitted")
            keyClick(Qt.Key_Plus)
            viewer.step(1)
            compare(stage.zoom, 1, "the next picture opens fitted")
        }
    }
}
