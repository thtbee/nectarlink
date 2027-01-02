// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Send files never just does nothing (#1328): a picker Qt still counts as
// open, one that couldn't be made, and one Windows closes at once all end
// in a picker on screen or a word to the person, and every try is logged.
Item {
    id: root

    // Behaves as QtQuick.Dialogs does: open() does nothing while visible,
    // close() hides it and says rejected.
    component FakePicker: QtObject {
        property bool visible: false
        property bool canShow: true
        property bool closesAtOnce: false
        property int opens: 0
        // Windows' picker after close(): its thread still answers, and an
        // answer that lands while Qt is starting the next one crashes Qt
        // (#1626). `crashed` says when that would have happened.
        property bool windows: false
        property bool starting: false
        property bool crashed: false
        signal rejected()
        function open() {
            if (visible)
                return
            opens++
            visible = canShow
            // Windows' picker runs on a thread of its own: its answer comes later.
            if (visible && closesAtOnce)
                Qt.callLater(closeNow)
            if (visible && windows) {
                starting = true
                Qt.callLater(started)
            }
        }
        function started() {
            starting = false
        }
        function closeNow() {
            visible = false
            rejected()
        }
        function close() {
            if (!visible)
                return
            visible = false
            rejected()
            // Closed while Qt is still starting it: Qt starts it all the same.
            if (starting)
                crashed = true
            if (windows)
                Qt.callLater(lateAnswer)
        }
        function lateAnswer() {
            if (starting)
                crashed = true
            close()
        }
    }

    Component { id: pickerComponent; FakePicker {} }
    Component { id: openerComponent; PickerOpener {} }

    TestCase {
        name: "PickerOpener"

        function init() {
            AppController.filePickerReports = []
        }

        function outcomes() {
            return AppController.filePickerReports.map(r => r.what + ":" + r.outcome)
        }

        function test_a_picker_that_opens_is_logged() {
            const opener = createTemporaryObject(openerComponent, root)
            const picker = createTemporaryObject(pickerComponent, root)
            compare(opener.open(picker, "send_files", null), "opened")
            verify(picker.visible)
            compare(outcomes(), ["send_files:opened"])
        }

        function test_a_picker_still_counted_as_open_gives_way_to_qts_own() {
            const opener = createTemporaryObject(openerComponent, root)
            const picker = createTemporaryObject(pickerComponent, root)
            const qt = createTemporaryObject(pickerComponent, root)
            // Qt thinks the last one is open, but nothing is on screen.
            picker.visible = true
            compare(opener.open(picker, "send_files", qt), "fallback")
            verify(!picker.visible)
            verify(qt.visible)
            compare(outcomes(), ["send_files:fallback"])
        }

        function test_windows_picker_opened_again_at_once_would_crash() {
            // What PickerOpener must not do: close() then open() the same one.
            const picker = createTemporaryObject(pickerComponent, root, { windows: true })
            picker.visible = true
            picker.close()
            picker.open()
            tryVerify(() => !picker.starting, 1000)
            verify(picker.crashed)
        }

        function test_a_picker_closed_while_counted_open_is_not_opened_again() {
            const opener = createTemporaryObject(openerComponent, root, { instantMs: 0 })
            const picker = createTemporaryObject(pickerComponent, root, { windows: true })
            const qt = createTemporaryObject(pickerComponent, root)
            picker.visible = true
            compare(opener.open(picker, "handoff", qt), "fallback")
            wait(50)
            verify(!picker.crashed)
            verify(qt.visible)
            // Not later either: nothing says when its late answer has come.
            qt.close()
            compare(opener.open(picker, "handoff", qt), "fallback")
            wait(50)
            verify(!picker.crashed)
            compare(picker.opens, 0)
            compare(qt.opens, 2)
            compare(outcomes(), ["handoff:fallback", "handoff:fallback"])
        }

        function test_a_double_click_leaves_the_picker_that_is_coming_up() {
            const opener = createTemporaryObject(openerComponent, root, { startMs: 100 })
            const picker = createTemporaryObject(pickerComponent, root, { windows: true })
            const qt = createTemporaryObject(pickerComponent, root)
            compare(opener.open(picker, "send_files", qt), "opened")
            compare(opener.open(picker, "send_files", qt), "opened")
            wait(20)
            verify(!picker.crashed)
            verify(picker.visible)
            verify(!qt.visible)
            compare(picker.opens, 1)
            compare(outcomes(), ["send_files:opened"])
            // Still counted as open much later, it isn't on screen: Qt's own opens.
            wait(200)
            compare(opener.open(picker, "send_files", qt), "fallback")
            verify(qt.visible)
            // And a double-click on that one leaves it too.
            opener.open(picker, "send_files", qt)
            verify(qt.visible)
            compare(qt.opens, 1)
        }

        function test_a_picker_cancelled_quickly_opens_again_at_once() {
            const opener = createTemporaryObject(openerComponent, root, { instantMs: 0 })
            const picker = createTemporaryObject(pickerComponent, root)
            opener.open(picker, "send_files", null)
            picker.closeNow()
            compare(opener.open(picker, "send_files", null), "opened")
            compare(picker.opens, 2)
        }

        function test_without_qts_own_a_picker_counted_open_is_told() {
            const opener = createTemporaryObject(openerComponent, root)
            const picker = createTemporaryObject(pickerComponent, root, { windows: true })
            picker.visible = true
            compare(opener.open(picker, "handoff", null), "failed")
            wait(50)
            verify(!picker.crashed)
            verify(!picker.visible)
            compare(picker.opens, 0)
            compare(outcomes(), ["handoff:failed"])
        }

        function test_a_picker_that_closed_by_itself_opens_again() {
            const opener = createTemporaryObject(openerComponent, root, { instantMs: 0 })
            const picker = createTemporaryObject(pickerComponent, root, { windows: true })
            const qt = createTemporaryObject(pickerComponent, root)
            compare(opener.open(picker, "send_files", qt), "opened")
            picker.closeNow()
            compare(opener.open(picker, "send_files", qt), "opened")
            compare(picker.opens, 2)
            verify(!qt.visible)
        }

        function test_a_picker_that_never_opens_is_told() {
            const opener = createTemporaryObject(openerComponent, root)
            const picker = createTemporaryObject(pickerComponent, root, { canShow: false })
            compare(opener.open(picker, "send_files", null), "failed")
            compare(outcomes(), ["send_files:failed"])
        }

        function test_a_picker_windows_closes_at_once_gives_way_to_qts_own() {
            const opener = createTemporaryObject(openerComponent, root)
            const picker = createTemporaryObject(pickerComponent, root, { closesAtOnce: true })
            const qt = createTemporaryObject(pickerComponent, root)
            compare(opener.open(picker, "send_files", qt), "opened")
            tryVerify(() => qt.visible, 1000, "Qt's own picker is on screen")
            compare(outcomes(), ["send_files:opened", "send_files:fallback"])
        }

        function test_when_qts_own_closes_at_once_too_it_is_told() {
            const opener = createTemporaryObject(openerComponent, root)
            const picker = createTemporaryObject(pickerComponent, root, { closesAtOnce: true })
            const qt = createTemporaryObject(pickerComponent, root, { closesAtOnce: true })
            opener.open(picker, "send_files", qt)
            tryVerify(() => outcomes().indexOf("send_files:failed") >= 0, 1000, JSON.stringify(outcomes()))
            compare(outcomes(), ["send_files:opened", "send_files:fallback", "send_files:failed"])
        }

        function test_cancelling_later_is_not_a_failure() {
            const opener = createTemporaryObject(openerComponent, root, { instantMs: 50 })
            const picker = createTemporaryObject(pickerComponent, root)
            const qt = createTemporaryObject(pickerComponent, root)
            opener.open(picker, "send_files", qt)
            wait(120)
            picker.close()
            verify(!qt.visible)
            compare(outcomes(), ["send_files:opened"])
        }
    }
}
